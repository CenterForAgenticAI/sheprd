#![allow(clippy::unwrap_used)]
use super::*;
use sheprd_machine_broker_client::protocol::{
    BrokerSettings, CapacityInfo, ErrorCode, GuestOs, InstallInfo, InstallPhase, LeaseRole,
    LeaseSummary, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, MachineInfo, MachineState, Owner,
    OwnerKind, PROTOCOL_VERSION, Reply, Request, WireResponse, read_frame, write_frame,
};
use std::{
    os::unix::net::UnixListener,
    thread,
    time::{Duration, UNIX_EPOCH},
};

fn sample_machine(state: MachineState, driver: Option<LeaseSummary>) -> MachineInfo {
    MachineInfo {
        name: "simple-film-2".into(),
        guest_os: GuestOs::Macos,
        state,
        saved: false,
        ready: true,
        disk_bytes: 1024,
        driver,
        watchers: 0,
        disposable: false,
        source_image: None,
        parked: None,
    }
}

fn agent_lease() -> LeaseSummary {
    LeaseSummary {
        owner: Owner::new("claude-1", "Claude Code", OwnerKind::Agent).unwrap(),
        role: LeaseRole::Driver,
        disposable: false,
        source_image: None,
        expires_in_seconds: 60,
        paused_for_human: None,
    }
}

fn spawn_mock_broker(
    socket_path: &Path,
    broker_version: &'static str,
    settings_supported: bool,
    machines: Vec<MachineInfo>,
    install: Option<InstallInfo>,
) -> thread::JoinHandle<()> {
    let listener = UnixListener::bind(socket_path).unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        while let Ok(request) = read_frame::<Request>(&mut stream, MAX_REQUEST_BYTES) {
            let reply = match request {
                Request::Hello { .. } => WireResponse::ok(Reply::Hello {
                    protocol: PROTOCOL_VERSION,
                    broker_version: broker_version.to_owned(),
                    boot_id: "boot-test".into(),
                }),
                Request::Settings => {
                    if settings_supported {
                        WireResponse::ok(Reply::BrokerSettings {
                            settings: BrokerSettings::default(),
                            problem: None,
                        })
                    } else {
                        WireResponse::error(ErrorCode::Unsupported, "settings not supported")
                    }
                }
                Request::Status => WireResponse::ok(Reply::Status {
                    machines: machines.clone(),
                    images: Vec::new(),
                    capacity: CapacityInfo::new(1, 0, 2),
                    install: install.clone(),
                }),
                other => panic!("unexpected probe request: {other:?}"),
            };
            write_frame(&mut stream, &reply, MAX_RESPONSE_BYTES).unwrap();
        }
    })
}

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
fn parses_launchd_and_systemd_broker_service_programs() {
    let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>so.pen.sheprd.machine-broker</string>
  <key>ProgramArguments</key>
  <array>
    <string>/Applications/Sheprd &amp; Co.app/Contents/MacOS/sheprd-machine-broker</string>
    <string>serve</string>
  </array>
</dict>
</plist>"#;
    assert_eq!(
        launchd_program_from_plist(plist),
        Some(PathBuf::from(
            "/Applications/Sheprd & Co.app/Contents/MacOS/sheprd-machine-broker"
        ))
    );

    let unit = "[Service]\nExecStart=\"/opt/sheprd/sheprd-machine-broker\" \"serve\"\n";
    assert_eq!(
        systemd_program_from_unit(unit),
        Some(PathBuf::from("/opt/sheprd/sheprd-machine-broker"))
    );
}

#[test]
fn outdated_idle_broker_requests_restart_even_when_vm_is_running() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("broker.sock");
    let server = spawn_mock_broker(
        &socket,
        "20261222.384",
        true,
        vec![sample_machine(MachineState::Running, None)],
        None,
    );

    let verdict = broker_needs_restart_on_socket(&socket, Some("20261228.525"));
    assert_eq!(verdict, BrokerReconcile::RestartNeeded);
    server.join().unwrap();
}

#[test]
fn outdated_broker_with_active_lease_or_install_defers_restart() {
    let dir = tempfile::tempdir().unwrap();

    let busy_lease_sock = dir.path().join("busy-lease.sock");
    let server = spawn_mock_broker(
        &busy_lease_sock,
        "0.1.0",
        false,
        vec![sample_machine(MachineState::Running, Some(agent_lease()))],
        None,
    );
    assert_eq!(
        broker_needs_restart_on_socket(&busy_lease_sock, Some("20261228.525")),
        BrokerReconcile::Busy
    );
    server.join().unwrap();

    let busy_install_sock = dir.path().join("busy-install.sock");
    let server = spawn_mock_broker(
        &busy_install_sock,
        "0.1.0",
        false,
        Vec::new(),
        Some(InstallInfo {
            machine: "mac-new".into(),
            image: "macos".into(),
            phase: InstallPhase::Preparing,
            percent: Some(42),
        }),
    );
    assert_eq!(
        broker_needs_restart_on_socket(&busy_install_sock, Some("20261228.525")),
        BrokerReconcile::Busy
    );
    server.join().unwrap();

    // A previously failed install is not running, so restart is allowed.
    let failed_install_sock = dir.path().join("failed-install.sock");
    let server = spawn_mock_broker(
        &failed_install_sock,
        "0.1.0",
        false,
        Vec::new(),
        Some(InstallInfo {
            machine: "mac-new".into(),
            image: "macos".into(),
            phase: InstallPhase::Failed {
                message: "disk full".into(),
            },
            percent: None,
        }),
    );
    assert_eq!(
        broker_needs_restart_on_socket(&failed_install_sock, Some("20261228.525")),
        BrokerReconcile::RestartNeeded
    );
    server.join().unwrap();
}

#[test]
fn current_release_broker_and_legacy_dev_broker_are_classified_correctly() {
    let dir = tempfile::tempdir().unwrap();

    let current_sock = dir.path().join("current.sock");
    let server = spawn_mock_broker(&current_sock, "20261228.525", true, Vec::new(), None);
    assert_eq!(
        broker_needs_restart_on_socket(&current_sock, Some("20261228.525")),
        BrokerReconcile::Current
    );
    server.join().unwrap();

    // Even in a dev build (`expected_release: None`), a legacy pre-settings
    // broker is detected as outdated and restarted when idle.
    let legacy_sock = dir.path().join("legacy.sock");
    let server = spawn_mock_broker(&legacy_sock, "0.1.0", false, Vec::new(), None);
    assert_eq!(
        broker_needs_restart_on_socket(&legacy_sock, None),
        BrokerReconcile::RestartNeeded
    );
    server.join().unwrap();
}
