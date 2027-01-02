#![allow(clippy::unwrap_used)]
use crate::machine::broker::reconcile::*;
use std::{
    os::unix::net::UnixListener,
    thread,
    time::{Duration, UNIX_EPOCH},
};

#[test]
fn stale_bundled_menubar_is_detected_when_binary_is_newer_than_launch() {
    let dir = tempfile::tempdir().unwrap();
    let bundled = dir
        .path()
        .join("Sheprd.app/Contents/Helpers/SheprdVMMenuBar.app");
    let exe = bundled.join("Contents/MacOS/sheprd-vm-menubar");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"new-binary").unwrap();

    let launched = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let newer_stamp = launched + Duration::from_secs(60);

    let stale = RunningMenuBar {
        bundle_path: Some(bundled.clone()),
        executable_path: Some(exe.clone()),
        launched_at: Some(launched),
    };
    assert!(!current_bundled_client(&stale, &bundled, newer_stamp));
    assert!(is_stale_bundled_menubar(
        &stale,
        &bundled,
        Some(newer_stamp),
        None
    ));

    // Launched after (or at) the binary stamp is current, not stale.
    let fresh = RunningMenuBar {
        bundle_path: Some(bundled.clone()),
        executable_path: Some(exe),
        launched_at: Some(newer_stamp + Duration::from_secs(1)),
    };
    assert!(current_bundled_client(&fresh, &bundled, newer_stamp));
    assert!(!is_stale_bundled_menubar(
        &fresh,
        &bundled,
        Some(newer_stamp),
        None
    ));
}

#[test]
fn standalone_and_other_existing_app_bundles_are_never_marked_stale() {
    let dir = tempfile::tempdir().unwrap();
    let dev_bundled = dir
        .path()
        .join("target/debug/Sheprd.app/Contents/Helpers/SheprdVMMenuBar.app");
    let dev_exe = dev_bundled.join("Contents/MacOS/sheprd-vm-menubar");
    std::fs::create_dir_all(dev_exe.parent().unwrap()).unwrap();
    std::fs::write(&dev_exe, b"dev").unwrap();

    let prod_bundled = dir
        .path()
        .join("Applications/Sheprd.app/Contents/Helpers/SheprdVMMenuBar.app");
    let prod_exe = prod_bundled.join("Contents/MacOS/sheprd-vm-menubar");
    std::fs::create_dir_all(prod_exe.parent().unwrap()).unwrap();
    std::fs::write(&prod_exe, b"prod").unwrap();

    let standalone = dir.path().join("Applications/SheprdVMMenuBar.app");
    let standalone_exe = standalone.join("Contents/MacOS/sheprd-vm-menubar");
    std::fs::create_dir_all(standalone_exe.parent().unwrap()).unwrap();
    std::fs::write(&standalone_exe, b"standalone").unwrap();

    let launched = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let newer_stamp = launched + Duration::from_secs(3600);

    // Running /Applications/Sheprd.app's helper while launching a dev build: leave alone.
    let running_prod = RunningMenuBar {
        bundle_path: Some(prod_bundled),
        executable_path: Some(prod_exe),
        launched_at: Some(launched),
    };
    assert!(!is_stale_bundled_menubar(
        &running_prod,
        &dev_bundled,
        Some(newer_stamp),
        Some(&standalone)
    ));

    // Running standalone SheprdVMMenuBar.app: leave alone.
    let running_standalone = RunningMenuBar {
        bundle_path: Some(standalone.clone()),
        executable_path: Some(standalone_exe),
        launched_at: Some(launched),
    };
    assert!(!current_bundled_client(
        &running_standalone,
        &dev_bundled,
        launched
    ));
    assert!(!is_stale_bundled_menubar(
        &running_standalone,
        &dev_bundled,
        Some(newer_stamp),
        Some(&standalone)
    ));
}

#[test]
fn vanished_backup_bundle_in_same_applications_dir_is_marked_stale() {
    let dir = tempfile::tempdir().unwrap();
    let apps = dir.path().join("Applications");
    let bundled = apps.join("Sheprd.app/Contents/Helpers/SheprdVMMenuBar.app");
    let exe = bundled.join("Contents/MacOS/sheprd-vm-menubar");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"new").unwrap();

    let vanished_backup = apps.join(".Sheprd.app.backup-123/Contents/Helpers/SheprdVMMenuBar.app");
    let vanished_exe = vanished_backup.join("Contents/MacOS/sheprd-vm-menubar");
    let running = RunningMenuBar {
        bundle_path: Some(vanished_backup),
        executable_path: Some(vanished_exe),
        launched_at: Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000)),
    };
    assert!(is_stale_bundled_menubar(
        &running,
        &bundled,
        Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000)),
        None
    ));
}

#[test]
fn service_uses_its_own_socket_and_executable() {
    use sheprd_machine_broker::service::{
        MACOS_LABEL, ServiceConfig, render_launchd_plist, render_systemd_unit,
    };
    let config = ServiceConfig {
        program: "/Applications/Sheprd & Co.app/Contents/MacOS/sheprd-machine-broker".into(),
        socket: Some("/tmp/custom 100% & special.sock".into()),
        mcp_http: Some("127.0.0.1:7475".into()),
        tokens: Some("/tmp/tokens".into()),
        log_path: "/tmp/log".into(),
    };
    for args in [
        launchd_arguments(&render_launchd_plist(MACOS_LABEL, &config)),
        systemd_arguments(&render_systemd_unit(&config)),
    ] {
        let args = args.unwrap();
        assert_eq!(service_socket(&args, &config.program), config.socket);
        assert_eq!(service_socket(&args, Path::new("/other/broker")), None);
        assert_eq!(service_socket(&args[..3], &config.program), None);
    }
}

#[test]
fn only_known_older_releases_need_automatic_restart() {
    assert!(older_release("20261228.9", "20261228.10"));
    for version in ["20261228.10", "20261229.1", "0.1.0", "unknown"] {
        assert!(!older_release(version, "20261228.10"));
    }
}

#[test]
fn menu_bar_restart_requires_positive_identification() {
    let dir = tempfile::tempdir().unwrap();
    let apps = dir.path();
    let helper = "Contents/Helpers/SheprdVMMenuBar.app";
    let bundled = apps.join("Sheprd.app").join(helper);
    let unknown = RunningMenuBar {
        bundle_path: None,
        executable_path: None,
        launched_at: None,
    };
    assert!(!is_stale_bundled_menubar(
        &unknown,
        &bundled,
        Some(UNIX_EPOCH),
        None
    ));
    for unrelated in [
        "Other.app",
        ".Other.app.backup-123",
        "other/previous-installation",
    ] {
        let instance = RunningMenuBar {
            bundle_path: Some(apps.join(unrelated).join(helper)),
            ..unknown.clone()
        };
        assert!(!is_stale_bundled_menubar(
            &instance,
            &bundled,
            Some(UNIX_EPOCH),
            None
        ));
    }

    let previous = apps
        .join(".herdr-update-abcdef/previous-installation")
        .join(helper);
    let previous_exe = previous.join("Contents/MacOS/sheprd-vm-menubar");
    std::fs::create_dir_all(previous_exe.parent().unwrap()).unwrap();
    std::fs::write(&previous_exe, b"old").unwrap();
    let instance = RunningMenuBar {
        bundle_path: Some(previous),
        executable_path: Some(previous_exe),
        launched_at: Some(UNIX_EPOCH),
    };
    assert!(is_stale_bundled_menubar(
        &instance,
        &bundled,
        Some(UNIX_EPOCH),
        None
    ));
    let dev = apps.join("Sheprd Dev.app").join(helper);
    assert!(!is_stale_bundled_menubar(
        &instance,
        &dev,
        Some(UNIX_EPOCH),
        None
    ));
}

#[test]
fn unreachable_embedded_broker_does_not_authorize_termination() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("unavailable.sock");
    let pid = std::process::id();
    assert!(connect_to_process(&socket, pid).is_none());
    let listener = UnixListener::bind(&socket).unwrap();
    let (connected, hang_up) = std::sync::mpsc::channel();
    let server = thread::spawn(move || {
        drop(listener.accept().unwrap());
        // macOS refuses to set up a socket whose other end is gone.
        let peer = listener.accept().unwrap();
        hang_up.recv().unwrap();
        drop(peer);
    });
    assert!(connect_to_process(&socket, pid + 1).is_none());
    let mut client = connect_to_process(&socket, pid).unwrap();
    connected.send(()).unwrap();
    assert!(!reserve_restart(&mut client));
    server.join().unwrap();
}

#[test]
fn only_a_new_service_process_can_confirm_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("service.sock");
    let pid = std::process::id();
    assert!(!replacement_is_ready(&socket, pid + 1, pid));
    let _listener = UnixListener::bind(&socket).unwrap();
    assert!(!replacement_is_ready(&socket, pid, pid));
    assert!(!replacement_is_ready(&socket, pid, pid + 1));
    assert!(replacement_is_ready(&socket, pid + 1, pid));
}
